# climon2-cli

CLI orchestration for `exec`, `attach`, `kill`, `list`, `monitor`, `relay` and
`home`. Each command, and each verb that has one, also works under its
one-letter shortcut (`e`, `a`, `k`, `l`, `m`, `r`, `h`); a name is never
matched by prefix. Every flag has a one-letter short form, and short forms
cluster (`-kd`). exec's options come before the command, in any order, each
at most once. `--force` (ADR 0014) is one of exec's options and the first
argument of attach, kill, list, monitor and relay. Commands, verbs and flags
are declared once, in `climon2_core::cli`, which also renders `c2 --help`,
`c2 -h <command>` and the usage hint a usage error prints.

`run(arguments: impl IntoIterator<Item = OsString>) -> Result<u32, Error>`
excludes argv[0]. `Error` exposes `code`, `message`, and optional absolute `logs`.
A successful ordinary or `--keep` exec, or attach, replaces the CLI process with
the metadata version's client; a successful detached exec returns 0; a successful monitor
or relay replaces it with the CLI's own version's `climon2-monitor` or
`climon2-relay`. Usage errors
(including a malformed session selector) are 2; climon2 failures are 125; daemon
startup preserves 126/127.

On Windows the CLI answers help, version and usage errors (#315) and runs
`list` (#316), `exec` (#317, #321), `attach` (#321), `kill` (#318, #321) and
`monitor` (#327) through the same general-log dispatch as Unix. The CLI
keeps no platform file (#1655): every difference between the systems is a
seam of `climon2-platform`, and `logged_run` in `src/lib.rs` is written once.
Each hand-off to the client, the monitor or the relay is `handoff::replace`.
Windows cannot replace a process, so where Unix execs the client or the
monitor the Windows CLI starts it and waits, by the launcher's rules,
through that seam: Ctrl+C and Ctrl+Break are the
client's, a close waits three seconds for the client and then exits 129, and
the CLI exits with the client's raw status. `kill` keeps the same console
rules while it waits (`handoff::wait_through_console_events`, which does
nothing on Unix). Before `exec` touches the home it resolves the command
as the daemon will (`command::representable`, #322, which every Unix
command passes); a `.bat` or
`.cmd` command with an argument `cmd.exe` cannot pass unchanged (CR, LF or
NUL) is a usage error, 2, and nothing starts. An ordinary `exec` that cannot start its client ends
the daemon it started (`daemon::stop`), as on Unix, where it signals the daemon's group.
`src/client.rs` holds what `attach` and `kill` share: selecting one live
session and the session version's client command.
Every command that uses a climon2 home checks its owner first, in `logged`,
before it prunes logs or starts, attaches, lists or kills anything (ADR 0014,
#133). Only a home that passes the check has its logs pruned: under `--force`,
and for `home` and `home release`, another host's process may still write one,
which cannot be told from here (#482). A home another machine or container owns exits 125 with the refusal,
unless `--force` was given (`CliArgs::Forced`; among `exec`'s options, in any
order with exec's other options, and first for the others). The owner
check runs before `exec`'s nested-session prompt. With `--force` a foreign or unreadable
record only warns, the home is used unclaimed, and `exec` passes
`--home-owner forced` to its daemon;
`--help` and `--version` never check. `home` and `home release`, in
`src/ownership.rs` (#403), use the home without checking it: `home` prints
the home, its owner and whether this host is the owner, claiming nothing;
`home release [--force]` removes the owner record whoever it names, a bad or
linked one (or an empty folder) itself, after a discovery pass that removes no
metadata: on the owner it refuses with 125 while any of
its sessions is live or not proven ended, and `--force` releases with a warning; on any other host, or when the owner
is unknown, it refuses with 125 while the home holds any session record, unless
`--force`. `list` logs a session created on another host (`session created on
another host is kept`, debug) and keeps it. `tests/owner.rs` (every OS):
`issue133_a_home_another_host_owns_is_refused_before_anything_else`,
`issue133_the_first_command_claims_the_home_for_this_host`,
`issue133_home_shows_the_owner_and_whether_this_host_is_it`,
`issue133_home_release_removes_any_owner_so_the_next_command_claims_the_home`,
`issue133_home_release_removes_a_bad_or_linked_record_itself`,
`issue133_a_non_owner_releases_a_home_with_sessions_only_with_force`,
`issue133_the_owner_releases_only_once_its_sessions_have_ended`,
`issue482_only_the_host_that_owns_a_home_deletes_its_old_logs` and, on Unix,
`issue133_home_release_is_refused_while_sessions_run_here`.
`tests/list_windows.rs` proves `list` with no sessions, the reclaim of a
stale session whose daemon has exited, the sessions it keeps, and a live
session listed to the width of a pinned-ConPTY console.
`tests/exec_windows.rs` runs a version folder of the CLI, daemon and pinned
ConPTY outside cargo's job (which refuses breakaway): a kept session is
listed as detached with its daemon in no job and ends with its command,
whose full status the daemon logs; the command sees the terminal identity
and its session ID at 80x24; a missing ConPTY file or a job the daemon
cannot leave is 125 with no daemon left. With `PATH` and `PATHEXT` of its
own (#322), the command resolves through the `PATH` folders in order and the
`PATHEXT` extensions in order (`WIN-07`); a missing command is 127 even when
the working directory holds it; a file on `PATH` that is not a program is
126; a batch argument with a line break is 2 with no home created, while a
program takes it; and a working directory over 260 characters, given through
the `CLIMON2_CLI_CWD` test hook because Windows cannot start the CLI there, is
126 with no daemon left (`WIN-11`). With the client executable and its library in the version folder too,
`kill` of a kept session exits 0 once the session is cleaned up, after
the pseudoconsole closed, the full five-second grace passed and the session
job ended a hidden-console child with `0xC000013A`. Where the Microsoft
Store build of PowerShell 7 is installed, a session runs it through its app
execution alias, in a job, and `kill` ends it (#393); elsewhere, such as on
CI, that test prints `SKIP` and passes. Without console handles,
`exec`, `attach` and the session's client refuse to run; Ctrl+C during `kill`
interrupts its client, and kill exits 130 with it; an ordinary `exec` whose
client is missing exits 125 and stops its daemon. A nested ordinary `exec`
keeps the nesting warning and its prompt on screen and starts nothing until
Enter; Ctrl+C exits 130 with no session or session log, and `--nested` starts
the session with neither warning nor wait (#139). It needs the daemon binary
built first (`cargo test -p climon2-daemon --test windows`), and the client
binary and library (`cargo test -p climon2-client --test library_windows`).
`tests/attach_deadline_windows.rs` (#323), with the same version folder,
proves that an ordinary session nobody attaches to within five seconds ends,
while the `CLIMON2_CLI_HOLD` test hook holds `exec` before its client. It
removes the harness's `CLIMON2_DAEMON_ATTACH_CLOCK`, which stands that wait
still for every other test's session (#1247). It is
a test binary of its own so that it never runs beside `exec_windows.rs`'s
kill tests.
`tests/monitor_windows.rs` drives the monitor on Windows (#327): without
console handles `c2 monitor` and `c2 m` refuse to start, and a missing
`climon2-monitor.exe` fails naming its version. From `pwsh`, with sessions
running `pwsh` scripts, the monitor lists them, the selector switches
between them, typed keys (Ctrl+C as `0x03`) reach only the selected one,
a resize redraws the monitor and resizes the selected session, a session
needing attention is toasted with one bell, the host hears only the
monitor's own attention reports, Ctrl+F jumps to it, and prefix+x exits 0
leaving every session running. Ctrl+Break gives the selected session's
console Ctrl+Break and no `0x03`, under both Windows Terminal models
(INP-07, #2295). Each of the others runs under both the Windows
Terminal and the VS Code host models. Closing the console ends the monitor
and leaves sessions running, and a library load held by an oplock leaves
the monitor responsive until it completes. A host that stops reading the
console's output for 5 s leaves the selected session controlled, and once
it reads again keys reach the session and prefix+x exits (#285). It needs the monitor binary
built first (`cargo test -p climon2-monitor`).
`tests/support/mod.rs` holds the packaged layout, home and `pwsh` profile
it shares with the smoke test.
`tests/packaged_windows.rs` is the Windows smoke test
(docs/for-humans/windows/qualification.md): in the harness's Windows Terminal model,
`pwsh` runs `c2 exec pwsh`, a command, a detach, `c2 list` and `c2 attach`,
which restores the session's screen, and `exit 7` reaches the outer shell;
and `0xC000013A`, `259` and `0xFFFFFFFF` from an ordinary `exec` pass through
the client, the CLI and `c2.exe` unchanged (`WIN-10`, #322).
The same file holds `WIN-01` and `WIN-02` (#323): closing the host of an
attached ordinary session ends the client with 129 and then the session;
closing the host of a client attached to a kept session leaves the
session running, and closing a shell a session was detached from leaves it
running too, each to be attached again; and after `c2 kill` two attached
clients of a `pwsh`, `powershell` or `cmd.exe` session both exit with
`0xC000013A`. It installs the zip `CLIMON2_E2E_ARCHIVE` names, as the Windows Test job does, or
else this build's binaries in the same layout, which also needs the launcher
(`cargo test -p climon2-launcher`).
`tests/host_models_windows.rs` (#325) installs the product the same way and
drives it under both host models: the key table and the host's focus reports
reach a session as the bytes a terminal sends, ConPTY's start-up negotiation
never reaches the host, a resize reaches the session, `exec` and `attach`
refuse a redirected stdin or stdout, and under the VS Code model closing the
host, `c2 kill`, detach and reattach behave as under Windows Terminal.
`tests/sessions_windows.rs` (#328) installs it the same way for the Windows
forms of the killed-process and log-privacy scenarios: a session's shell
ended with `TerminateProcess(…, 1)` exits 1 through the client, the CLI and
the launcher; a killed client leaves its session to the leave policy, which
ends a child the console's close did not reach only after the full grace; a
killed daemon is reported once with its log folder, takes its command with
its job, and leaves a stale session `c2 list` reclaims; and with tracing on,
no environment, argument or typed secret reaches a log, while every log,
metadata file and managed folder carries the private descriptor. The Windows
Test job runs it; the Windows gate leaves it out of each mutant's run.
`tests/idle_windows.rs` (#1926, #1921) counts the turns of a session's daemon
on clocks that stand still: one for each step of the clock, while its command
prints nothing and after its command left the console. On the same clocks, a
client that writes after the session's end still reads the command's result
(#2224), also one with megabytes still to read (#2136), and one with requests
in flight still reads why its connection ended, and holds it for five seconds
at most (#2229). It needs the daemon's
test hooks, so the Windows test hooks job runs it.
`tests/detaching_windows.rs` (#2213) detaches from `c2 attach` while a
synchronized update keeps the restoration from starting: the client leaves with
status 0, and no key typed with the detach reaches the command. The same job
runs it.
`tests/fullscreen_windows.rs` (#328) runs the pinned vim and Microsoft Edit
(`climon2-test-term`'s `App`) under both host models: from a session's `pwsh`
each opens a document, adds a line, detaches, reattaches restored, follows a
resize, saves and quits to the shell's restored main screen; and `c2 kill` of
a session running either ends its client with the status Windows keeps for the
app: `0x1` for vim, `0` or `0xC000013A` for Edit (#2179). Like `sessions_windows.rs`, it stays out of each mutant's run.
`tests/shells_windows.rs` (#328) runs the shell subset: from Windows
PowerShell 5.1 and from `cmd.exe`, a session of the same shell starts, runs a
command, passes a child's status, is interrupted by Ctrl+C, detaches,
reattaches restored, and gives the outer shell 7 on `exit 7` and
`0xC000013A` when killed. It too stays out of each mutant's run.
`tests/smoke_windows.rs` and `tests/scenarios_windows.rs` with
`tests/scenarios_windows_relays.rs` (#1661) are the two tiers a pull
request runs on Windows (ADR 0026, #1588, #1663): the smoke test, the same
scenario as `packaged_windows.rs`'s, in the Smoke job of every pull request,
and the nine Windows platform scenarios, each cut down to its chain and named
by its scenario ID, in the Scenarios job of a pull request whose change
affects Windows. Both run against the zip `CLIMON2_E2E_ARCHIVE` names. The
files they were cut from, and the CLI's other Windows tests, run in the full
Windows Test job on a push to `main`, a tag and a release (owner decision on
#1663, 2026-12-21), and on a pull request that changes one of them or
`tests/support/` (#2009). Those that check more in a test build than against the zip
run again beside it on programs built with their test hooks, in the Windows
Test hooks job (#1827). The smoke test also judges a mutant of the launcher's or
the installer's listed Windows file; the platform scenarios stay out of each
mutant's run.

The `test-hooks` feature adds `CLIMON2_CLI_HOLD` (the client hand-off waits
for a file) and `CLIMON2_CLI_CWD` (it stands in for the working directory the
session's command starts in). It also turns on `climon2-platform`'s
`test-hooks`, whose `CLIMON2_PROMPT_TRACE=<path>` makes the Windows prompt
append a line to that file for each console input record it takes, so a test
whose key started nothing can say whether the key reached the prompt. On Unix `climon2-test-term` enables it; on
Windows the CLI's dev-dependency on itself does. Release builds never do.

Home is resolved, created and canonicalized once. Common dispatch opens the
general log, and prunes old logs in a home this host owns, before any command. Exec reads and validates the
whole `config.toml`, its `monitor` section included, then, unless detached,
checks stdin and stdout TTYs, all before any session side effect. It resolves
canonical companions
from its own canonical version-layout path and generates one v4 GUID. Core
projects the exact OS-string command environment (a depth overflow is 125
here, recorded in the general log, which the error names). It then resolves
the runtime directory, the one `runtime.directory` names included, and the
working directory (126), so a start bound to fail is never offered. Then, for a
nested start (by the same `enclosing` check) without `--nested` (#139), a
detached exec prints core's
nesting warning to stderr. An exec that attaches instead opens
`climon2-platform`'s `terminal::Prompt` on stdin and stdout, both terminals:
raw, earlier input discarded, the warning and core's `PROMPT` written to
stdout, so a redirected stderr cannot hide them. It reads one key at a time,
leaving input after the answer to the client, until Enter, which starts the
session, or Ctrl+C, which exits 130, as Ctrl+C in a client does; a lost
terminal exits 129, as does a hang-up while opening the terminal or showing
the prompt (`terminal::ask`), and a hang-up, interrupt, quit or termination signal
(Ctrl+Break or a close on Windows) restores the terminal and exits 128 +
signal (`0xC000013A` for Ctrl+Break). None creates a session log, socket or
daemon. Only then
does exec switch to the linked session log and start the daemon, which
creates the socket. Core
provides the depth/ordinal rules; `TERM=xterm-256color` and
`COLORTERM=truecolor` are always set. The command's inherited `CLIMON2_HOME`
and `CLIMON2_LOG` are not rewritten. The initial size is the stdin terminal's,
or 80x24 when stdin is not a terminal (only possible for detached exec). It
is taken as the daemon starts, after any nested prompt, so for a nested
start it is the size when Enter answers the prompt (#437).

`--name`, `--color` and `--note` (#600) are checked by core's parser, with the
check the daemon applies to Set annotations, so a bad value is a usage error
before any of this. `exec` hands them to the daemon in the
`CLIMON2_SESSION_ANNOTATIONS` environment variable, and the daemon fails its
startup when it cannot use them. Nothing logs them or writes them to metadata.

Daemon startup uses the exact private interface documented in
`../climon2-daemon/README.md`, including `--scrollback-max-rows` and the
notification assembly limits (`--assembly-records`, `--assembly-bytes`,
`--assembly-ms`, from `monitor.limits`) and the largest clipboard copy
(`--clipboard-kib`, from `monitor.limits.payload.clipboard_kib`, ADR 0023)
from the validated configuration and `--lifetime ordinary|kept`; readiness fd and
untouched command arguments are appended inside the platform spawn callback. The
real five-second readiness deadline cleans metadata/socket on failure. After
Ready, an armed guard sends TERM to the daemon, waits up to six seconds, then
KILLs it if metadata/client handoff fails. Detached exec instead disarms the
guard, leaving the session running, writes the session ID and a newline to
stdout and exits 0; when stdout cannot be written, it only logs that and still
exits 0. `--keep` exec disarms the guard too, then hands off as ordinary exec
does; if the handoff fails, the error keeps its status and adds
`; session <id> is still running; attach with: c2 attach <id>` (#423). The exact frozen client invocation is derived
from the published metadata; client home/filter configuration travels only
through its environment, and the validated client settings through the
`CLIMON2_CLIENT_STARTUP` envelope.

`list`, `attach` and `kill` share one discovery pass from
[`climon2-discovery`](../climon2-discovery/README.md), through
`list::discover_live(home)`. It reads whole metadata files
(`MetadataLimits::UNBOUNDED`), removes stale metadata
(`StaleMetadata::Remove`), and keeps only live sessions, newest created first
with ascending session ID breaking ties. `list::LiveSession` is the library's
type. The library logs nothing: the CLI logs each pass's diagnostics on the
calling thread, so the general log records them under the CLI's own target, as
before the extraction. They are `invalid session metadata` (warn) once per
invalid entry; then one per probe that proves nothing or fails its cleanup:
`session probe did not match` (debug, `responded=`), `session connection
failed` (debug, `errno=`), `refused connection belongs to a live daemon`
(debug), `daemon identity is uncertain` (warn, `errno=`; Linux also warns when
the daemon's stable identity is unavailable) and `stale session cleanup failed`
(warn, `errno=`); then `malformed hello extensions` (warn, `session=`) for each
live session whose capabilities, state or annotations are malformed.

The parent-owned list interface is `list::run(home: &Path, json: bool) ->
io::Result<()>`, called after common logging/pruning. Columns are SESSION,
CREATED, VERSION, STATE and CLIENTS (from the daemon's hello extensions,
`unknown` when not advertised or malformed, which is logged), NAME (from the
same hello reply, `-` when there is none, escaped as COMMAND is), COMMAND and
ARGS; `--json` adds a `state` object or `null`, and `name`, `color` and
`note`, each a string or `null` (#600). The names cost no second exchange, no
configuration and no client.

Attach discovers live sessions and resolves an exact ID or unique prefix (1 to
32 hex digits; none or several matches is 125). It then requires the daemon's
`attach` and `client-startup-v1` capabilities, refuses self-attachment
(`cannot attach to the current session`), when `climon2-platform`'s
`enclosing::current` says it runs inside that session (#681), and non-TTY use
(`c2 attach needs a terminal`), validates only the `client` configuration,
and replaces the CLI with the version-matched client carrying an `attach`
envelope, overwriting any inherited one.

Monitor takes no arguments (any is a usage error, 2). After the common general
log is opened, it finds `<executable home>/<own version>/climon2-monitor` with
the same layout code used for the client and daemon, then replaces the CLI with
it, passing no arguments or envelope: the handoff is between executables of one
release and is not frozen. If that fails it reports
`cannot start the climon2 <version> monitor: …` with 125. The monitor resolves
the home and reads its configuration itself.

Relay (#499) takes one flag, `--listen <ip>:<port>` (`-l`), which can be
repeated. Each value is an IP literal and a port, IPv4 or IPv6. Anything else,
or an address given twice, is a usage error (2). After the common
general log is opened, it finds `<executable home>/<own version>/climon2-relay`
the same way and replaces the CLI with it, passing the flags on as they were
parsed. If that fails it reports `cannot start the climon2 <version> relay: …`
with 125. The relay falls back to the addresses it last listened on, needs a
terminal and takes the home's relay lock itself ([`climon2-relay`](../climon2-relay/README.md)).
Tested by `tests/relay.rs`, with a recording relay in a version folder.

Kill never reads configuration. It selects one live session the same way,
requires the `kill` and `client-startup-v1` capabilities, and spawns that
session's version of the client with a `kill` envelope and null stdin/stdout.
One thirty-second backstop runs from selection to confirmation; the client's
own status is returned (0 after confirmed termination). On expiry the CLI kills
and reaps only its own helper and fails with 125
`termination of session <id> was not confirmed`. The client kills through its
version folder's client library (#100), whose ten-second `kill_ms` runs from
submitting the Kill and reports an expiry with the same message. The CLI cannot
see when its client has started, so the backstop is the client's twenty-second
start-up bound (launch, library load and instance creation, which a virus scan
of a cold first launch slows) plus `kill_ms` (#470). Both failures read the
same but for the log they name: the client's names its session's log folder,
the CLI's the general log. With `test-hooks` only, the thirty seconds run on
the CLI's hook clock (`CLIMON2_CLI_CLOCK`, `src/deadlines.rs`), and the client
kill starts runs on that clock too unless kill's environment names the client
one of its own (`CLIMON2_CLIENT_CLOCK`), so a test that stands the CLI's clock
still holds both deadlines (#1260). Ordinary attach goes through the same
library (#101). The exec tests' private installation therefore carries the
library beside the client, and a test that wraps the real client keeps it as
`climon2-client` in a folder of its release, beside that library.

With `test-hooks` only, `CLIMON2_CLI_HOLD=<path>` makes exec, after the daemon
is ready and immediately before the client starts, create `<path>` with its
extension replaced by `.held`, then wait, without a bound, until `<path>`
exists. It lets a test change the configuration between session start and
client start, and see the size the daemon gave the command before any client
resizes it (#437).

## Behavioral evidence

`tests/exec.rs` drives copied real sibling binaries in a version install layout.
Its session daemons' turn clock stands still (`CLIMON2_DAEMON_CLOCK`, a test
hook), so a client that a loaded machine starts late still finds its session
(#1189). The clocks its daemons' start-up and the CLI's own deadlines run on
stand still too (`CLIMON2_DAEMON_STARTUP_CLOCK` and `CLIMON2_CLI_CLOCK`, test
hooks, #1226); `never_ready_daemon_is_killed_at_its_five_second_deadline`
moves a CLI clock of its own past the product's five seconds. Its kills run on
the CLI's clock, the client's too (#1260); the tests of those limits move a
clock of their own past the product's:

- `exec_rejects_non_tty_before_creating_a_session`,
  `exec_requires_both_stdin_and_stdout_ttys_but_not_stderr`
- `invalid_exec_config_is_rejected_before_session_side_effects`
- `packaged_exec_preserves_final_command_status`
- `packaged_exec_preserves_runtime_argv_cwd_environment_and_initial_size`
- `exec_restores_a_waiting_alternate_screen_without_application_redraw`
- `packaged_client_can_detach_and_reattach_to_a_live_session`
- `nested_warning_uses_exact_ordinal_and_overflow_never_spawns`
- `a_nested_start_keeps_its_warning_on_screen_until_enter_and_ctrl_c_cancels_it`,
  `neither_a_top_level_nor_a_deliberate_nested_start_warns_or_waits`,
  `a_nested_detached_start_warns_without_waiting_unless_deliberate`,
  `the_nested_prompt_shows_on_the_terminal_when_stderr_is_redirected`,
  `a_signal_while_the_prompt_waits_exits_with_its_status_and_restores_the_terminal`,
  `after_enter_sigterm_and_sighup_end_exec_while_the_session_starts`,
  `a_nested_start_from_a_deleted_working_directory_fails_before_the_prompt`
  (#139)
- `a_resize_while_the_prompt_waits_is_the_size_the_session_starts_at`
  (#437; uses `CLIMON2_CLI_HOLD`). `tests/exec_windows.rs` has a test of the
  same name, and also
  `a_held_cli_leaves_its_session_without_a_client_until_it_goes_on`, which
  shows what `CLIMON2_CLI_HOLD` holds back, and
  `the_tests_start_exec_outside_the_session_they_run_in`, which runs again
  with `CLIMON2_SESSION_ID` and `CLIMON2_SESSION_DEPTH` set and shows the
  tests' builders clear them.
- `actual_nested_bash_session_increments_depth_and_sees_the_fixed_terminal_identity`
- `startup_failure_codes_and_signal_exit_are_preserved`
- `resizing_outer_terminal_resizes_the_running_command`
- `missing_client_after_ready_cleans_command_and_names_version_with_logs`,
  `unexecutable_client_after_ready_cleans_daemon_and_command`,
  `never_ready_daemon_is_killed_at_its_real_five_second_deadline`
- `kill_terminates_a_detached_session_silently_after_cleanup`,
  `kill_while_attached_gives_the_client_the_signal_status`,
  `an_unconfirmed_kill_fails_at_the_deadline_and_reaps_only_its_helper`,
  `a_client_that_never_starts_is_stopped_at_the_backstop` (#470; a shell
  script stands in for the client)
- `attach_overwrites_an_inherited_kill_envelope`
- `a_config_edit_before_the_client_starts_changes_neither_client_nor_daemon`
  (uses `CLIMON2_CLI_HOLD`; also LIM-01, exec-provided assembly limits: a
  later edit leaves the daemon's notification assembly limits and its
  largest clipboard copy unchanged)

Kept-session exec (`exec --keep` and `exec --detached`, HDL-01, #423 and the
confirmed kept-session scenarios) is proven through the installed launcher in `../climon2-e2e/tests/kept.rs`;
its scenario table is in that crate's README.

`tests/attach.rs` covers selection and capability checks for attach and kill:
`a_selector_must_match_exactly_one_live_session`,
`a_session_without_attach_capabilities_is_refused`,
`a_session_cannot_attach_to_itself`, `attach_needs_a_terminal`,
`a_session_of_an_uninstalled_version_names_that_version`,
`attach_validates_only_the_client_configuration`,
`kill_selects_exactly_one_live_session`,
`kill_refuses_an_older_session_without_capabilities` and
`kill_of_an_uninstalled_version_names_that_version_and_ignores_config`.

The monitor acceptance-matrix cases proven here are listed under
[Specification mapping](#specification-mapping).

The `monitor`/`m` hand-off is proven through the installed launcher, `c2`, by `climon2-e2e` `tests/monitor.rs`:
`installed_monitor_and_m_open_the_same_monitor` (ENT-01),
`installed_monitor_arguments_are_a_usage_error` (derived argument refusal) and
`missing_installed_monitor_fails_naming_its_version`.
`tests/enclosing.rs` (#681) checks, through bare `c2`, that only a process on
the session's own terminal is inside it, on every platform.
`tests/scaffold.rs` checks the exact help and version output, each usage
error's problem line and hint, and that help anywhere but alone after a
command is an unknown option.

`tests/list.rs` covers discovery, stale cleanup and presentation, including
`list_shows_version_state_and_clients_only_when_advertised`,
`list_json_adds_the_state_object_or_null`,
`malformed_hello_extensions_are_logged_and_the_session_stays_live`,
`list_quotes_only_the_arguments_that_need_it`,
`list_args_that_exactly_fit_are_whole_and_one_cell_less_is_truncated` and
`every_probe_diagnostic_is_logged_once_with_its_errno` (DSC-06: the general
log keeps every probe diagnostic after the extraction).

An already absent stale socket is successful cleanup, not a warning. A
trickled then stalled hello reply still observes the single two-second
discovery deadline. With `test-hooks` only, the probes of `list`, `attach` and
`kill` set and check that deadline on the CLI's hook clock
(`CLIMON2_CLI_CLOCK`, `src/deadlines.rs`), so on a clock standing still a
daemon that a loaded machine lets answer late is still found (#2248).
`tests/exec.rs`
`list_waits_two_seconds_for_a_daemon_and_says_when_one_has_not_answered`
holds a real `c2 list` to the two seconds on that clock, and
`tests/probe_clock.rs` a real `c2 attach` and `c2 kill` (#2324).

`c2 list` shows a session whose probe reached that deadline as `unanswered`, and
as `"answered": false` in JSON (#2292). Every other uncertain session stays out of
the list, as before: one that closed the connection, as one that is ending does,
one that sent something else than its hello, and one whose socket cannot be
connected to. `attach` and `kill` choose only from the sessions that answered, and
when none matches they name a match that did not answer, whatever the reason.

The list, attach and kill tests above run unchanged after discovery moved into
`climon2-discovery`. Those that run a discovery pass are the CLI part of DSC-06:
their doc comments cite it, and the specification mapping below names them. The
DSC-06 Contract case and the library's own cases are in that crate's tests.

The generic terminal fixture is a test-hooks-only binary. Cross-package binaries
are found beside the integration-test executable; no test invokes Cargo.
The exact-environment check also launches the fixture directly, accounting only
for LLVM's independently observed pre-main marker while rejecting unknown keys.
Ordinary cases share one immutable copied install layout with isolated data
homes. Cases that remove or change executable permissions get private copies.
Leak checks await asynchronous daemon cleanup and inspect unique process markers,
metadata and sockets; fixture cleanup also terminates owned processes on panic.

Typed input follows [`climon2-e2e`'s rule](../climon2-e2e/README.md): a client
discards keys typed while it restores (the detach keys excepted), so before input that must reach the session
`type_until` retypes a harmless line until its echo appears, and the input is then
sent once. Where typing would only end the command, the command waits instead for
an acknowledgement file the test creates (the fixture's `FIXTURE_REPORT_RELEASE`);
the zero-size case's fixture prints the size and exits, so that test types nothing.

## Specification mapping

| Scenario | Named test |
|---|---|
| CFG-01 (exec case): exec refuses invalid `monitor` settings, as it does an invalid `scrollback`, before a session exists | `invalid_exec_config_is_rejected_before_session_side_effects` (`tests/exec.rs`) |
| LIM-01 (exec-provided assembly limits): exec passes the notification assembly limits it validated to the daemon, and a later configuration edit leaves them unchanged | `a_config_edit_before_the_client_starts_changes_neither_client_nor_daemon` (`tests/exec.rs`) |
| LIM-01 (exec-provided clipboard limit, ADR 0023): exec passes the largest clipboard copy it validated to the daemon, and a later configuration edit leaves it unchanged | `a_config_edit_before_the_client_starts_changes_neither_client_nor_daemon` (`tests/exec.rs`) |
| CFG-01 (attach case): attach ignores an invalid `monitor` section, validating only `client` | `attach_validates_only_the_client_configuration` (`tests/attach.rs`) |
| DSC-06 (CLI part): `list` discovery, stale cleanup, probing, ordering and output are unchanged after discovery moved into `climon2-discovery` | `tests/list.rs`: `malformed_metadata_is_hidden_warned_and_never_deleted`, `stale_cleanup_requires_connection_refusal_and_proven_dead_identity`, `uncertain_linux_daemon_identity_is_warned_and_metadata_is_retained` (Linux), `already_missing_stale_socket_does_not_report_cleanup_failure`, `gone_pid_is_stale_but_wrong_or_malformed_hello_never_is`, `list_args_fit_the_real_stdout_terminal_width`, `live_daemon_list_preserves_the_controlling_session_and_json_arguments`, `failed_hello_retains_artifacts_under_a_single_two_second_deadline`, `stalled_partial_hello_does_not_block_past_the_discovery_deadline`, `stale_metadata_cannot_unlink_a_regular_file_as_a_socket`, `frozen_probes_are_concurrent_and_sort_newest_first`, `malformed_hello_extensions_are_logged_and_the_session_stays_live` |
| DSC-06 (CLI part): `attach` and `kill` select exactly one live session and refuse the sessions they cannot serve, as before | `tests/attach.rs`: `a_selector_must_match_exactly_one_live_session`, `a_session_without_attach_capabilities_is_refused`, `a_session_cannot_attach_to_itself`, `attach_needs_a_terminal`, `a_session_of_an_uninstalled_version_names_that_version`, `kill_selects_exactly_one_live_session`, `kill_refuses_an_older_session_without_capabilities`, `kill_of_an_uninstalled_version_names_that_version_and_ignores_config`, `attach_validates_only_the_client_configuration` |
| DSC-06 (CLI part): `attach` and `kill` of real sessions, with their statuses and cleanup, are unchanged | `tests/exec.rs`: `packaged_client_can_detach_and_reattach_to_a_live_session`, `kill_terminates_a_detached_session_silently_after_cleanup`, `kill_while_attached_gives_the_client_the_signal_status`, `attach_overwrites_an_inherited_kill_envelope`, `an_unconfirmed_kill_fails_at_the_deadline_and_reaps_only_its_helper` |
| #470: a client that starts later than the old ten-second deadline still confirms the kill; one that never starts is stopped and reaped at the thirty-second backstop with 125 | `src/kill.rs`, on a clock the test moves: `a_helper_that_starts_late_still_has_all_of_its_own_ten_seconds`, `a_helper_still_running_at_thirty_seconds_is_stopped_and_reaped`; `tests/exec.rs`: `a_client_that_never_starts_is_stopped_at_the_backstop` |
| #600 (exec): the session has its name, colour and note from the start, detached or nested, and they are in no metadata, log or command environment; a bad value is refused before anything starts; a daemon that cannot take them fails the start | `tests/exec/annotations.rs`; `packaged_exec_preserves_runtime_argv_cwd_environment_and_initial_size` (`tests/exec.rs`); on Windows `a_session_starts_with_the_annotations_exec_is_given` (`tests/exec_windows.rs`) |
| #600 (list): NAME, and `name`, `color` and `note` in JSON, come from the one hello reply; no control sequence reaches the terminal, and a session that does not answer takes no other's name away | `tests/list.rs`: `list_names_each_session_and_prints_no_control_sequence`, `list_json_adds_the_name_color_and_note_or_null`, `list_names_sessions_from_the_hello_reply_alone` |
| #2292: `list` says, in the table and in JSON, that a session did not answer in two seconds, and says it of no session that has ended | `tests/list_unanswered.rs`, on Linux, macOS and Windows: `a_session_that_does_not_answer_in_two_seconds_is_listed_as_unanswered`, `a_session_that_has_ended_is_not_listed_as_unanswered`; with a real daemon, `tests/exec.rs`: `list_waits_two_seconds_for_a_daemon_and_says_when_one_has_not_answered` |
| #2324: `attach` and `kill` find a session that answers just short of two seconds, and name one that has not answered at two seconds, on the CLI's hook clock | `tests/probe_clock.rs`, on Linux, macOS and Windows: `attach_waits_two_seconds_for_its_session_to_answer`, `kill_waits_two_seconds_for_its_session_to_answer` |
| DSC-06 (CLI part): the general log keeps each probe diagnostic, once per session, with its level, target and errno | `tests/list.rs`: `every_probe_diagnostic_is_logged_once_with_its_errno` |
| WIN-01 Contract (docs/for-humans/windows/qualification.md): closing the host ends an attached ordinary session's client with 129 and the session with it, leaves a kept session running, and a detached session survives and reattaches, under both host models | `tests/packaged_windows.rs`: `closing_the_host_ends_the_client_with_129_and_the_ordinary_session_with_it`, `closing_the_host_of_a_kept_sessions_client_leaves_the_session_running`, `a_detached_session_survives_its_host_closing_and_reattaches`; `tests/host_models_windows.rs`: `closing_a_vs_code_host_hangs_up_its_ordinary_session`, `a_kept_session_outlives_a_closed_vs_code_host_and_reattaches_restored` |
| WIN-02 Contract: `c2 kill` ends every attached client of a `pwsh`, `powershell` or `cmd.exe` session with the shell's measured close status, and the client of a vim or Microsoft Edit session with the status Windows keeps for the app (vim `0x1`; Edit `0` or `0xC000013A`, whichever way it ended) | `tests/packaged_windows.rs`: `kill_ends_every_attached_client_with_the_shells_close_status`; `tests/fullscreen_windows.rs`: `kill_ends_an_apps_attached_client_with_the_apps_close_status` |
| WIN-03 Contract: a job that allows breakaway leaves the session alive after the host; a job that refuses it, or `pwsh`'s `Start-Process -Wait`, exits 125; under Windows PowerShell 5.1's `Start-Process -Wait` no daemon stays in the job | `tests/packaged_windows.rs`: `from_a_job_that_allows_breakaway_exec_starts_a_session_that_survives_the_host`, `from_a_job_that_refuses_breakaway_exec_exits_125`, `through_start_process_wait_from_pwsh_exec_exits_125`, `through_start_process_wait_from_windows_powershell_no_daemon_stays_in_the_job` |
| WIN-04 Contract: the key table reaches the session as the expected bytes under each host model | `tests/host_models_windows.rs`: `the_key_table_arrives_in_the_session_as_the_expected_bytes_under_windows_terminal`, `the_key_table_arrives_in_the_session_as_the_expected_bytes_under_an_older_windows_terminal`, `the_key_table_arrives_in_the_session_as_the_expected_bytes_under_vs_code` |
| WIN-05 Contract: `exec` and `attach` refuse a redirected stdin or stdout | `tests/host_models_windows.rs`: `exec_and_attach_refuse_a_redirected_stdin_or_stdout` |
| WIN-06 Contract: with a bundled ConPTY file missing, `exec` exits 125 | `tests/exec_windows.rs`: `exec_exits_125_when_a_bundled_conpty_file_is_missing` |
| WIN-07 Contract: commands resolve in `PATH` and `PATHEXT` order, and a batch argument `cmd.exe` cannot represent exits 2 | `tests/exec_windows.rs`: `a_command_resolves_through_path_and_pathext_in_order`, `a_batch_argument_cmd_cannot_represent_exits_2_before_anything_starts` |
| WIN-08 Contract: ConPTY's start-up negotiation never reaches the host, under each host model | `tests/host_models_windows.rs`: `a_session_negotiates_nothing_with_the_host_and_follows_its_size_under_windows_terminal`, `a_session_negotiates_nothing_with_the_host_and_follows_its_size_under_vs_code` |
| WIN-09 Contract: Ctrl+Break under the Windows Terminal model ends a program using the default handler and the shell survives (#326) | `tests/packaged_windows.rs`: `ctrl_break_reaches_the_program_in_the_session_and_the_shell_survives` |
| WIN-10 Contract: `0xC000013A`, `259` and `0xFFFFFFFF` pass unchanged through the client, the CLI and the launcher | `tests/packaged_windows.rs`: `full_width_statuses_pass_through_the_client_the_cli_and_the_launcher` |
| WIN-11 Contract: `exec` from a working directory over 260 characters exits 126 | `tests/exec_windows.rs`: `exec_from_a_working_directory_over_260_characters_exits_126` |
| WIN-12 Contract: vim and Edit in a session edit, detach, reattach restored, follow a resize, save and quit | `tests/scenarios_windows.rs`: `win_12_vim_in_a_session_edits_detaches_reattaches_resizes_and_quits`, `win_12_edit_in_a_session_edits_detaches_reattaches_resizes_and_quits` |
| WIN-13 Contract: the whole-run privacy sweep finds no secret in a log and every file and folder private | `tests/scenarios_windows.rs`: `win_13_no_secret_reaches_a_log_and_every_file_and_folder_the_run_made_is_private` |
| WIN-14 Contract: a hub monitor shows and drives a real relayed session through its pseudoconsole, walking STR-01's chain | `tests/scenarios_windows_relays.rs`: `win_14_a_hub_monitor_shows_and_drives_a_real_session_through_its_pseudoconsole` |

## The look's scenarios on Windows (#1509)

The Windows forms of the monitor's look
(docs/for-humans/windows/qualification.md, "The look's Windows forms"): the
scenarios whose outcome ConPTY, console input or the Windows home could
change. `tests/look_windows.rs` drives `c2 m` from `pwsh` with `pwsh` programs in its
sessions, each scenario under both host models, and reads what was saved
from the home and from `c2 list --json`. A session's program that must show
what reached it puts its console input in VT input mode and writes each
byte it reads to a file. The scenarios are
`docs/for-humans/behaviour/monitor/acceptance.md`'s.

| Scenario | Named test |
|---|---|
| CHR-09 Monitor: the host's answers to OSC 4, 10 and 11 cross ConPTY both ways, and the contrast check follows them | `tests/look_windows.rs`: `chr_09_the_hosts_colour_answers_cross_conpty_both_ways_under_windows_terminal`, `chr_09_the_hosts_colour_answers_cross_conpty_both_ways_under_vs_code` |
| CHR-11 and STA-09 Monitor: at each host model's own environment Running has its fill, the screen behind the sessions list is darkened and the highlight is brightened | `tests/look_windows.rs`: `chr_11_each_hosts_own_defaults_draw_the_24_bit_look_under_windows_terminal`, `chr_11_each_hosts_own_defaults_draw_the_24_bit_look_under_vs_code` |
| CHR-03 Monitor: the frame crosses ConPTY in the session's colour, Toggle chrome is kept in the Windows home across a restart, and size records under 8 and under 4 rows give the bar and `Terminal too small` | `tests/look_windows.rs`: `chr_03_the_frame_crosses_conpty_and_the_choice_is_kept_under_windows_terminal`, `chr_03_the_frame_crosses_conpty_and_the_choice_is_kept_under_vs_code` |
| DRW-05 Monitor: a program in a session's pseudoconsole that turned focus reports on is told when the keys leave it and return | `tests/look_windows.rs`: `drw_05_focus_reports_reach_a_program_in_a_sessions_pseudoconsole_under_windows_terminal`, `drw_05_focus_reports_reach_a_program_in_a_sessions_pseudoconsole_under_vs_code` |
| CLP-04 Monitor: a drag and a right-click copy as one OSC 52 through ConPTY; the paste a host puts within a right-click that copied is dropped; a press reaches a program that takes mouse reports | `tests/look_windows.rs`: `clp_04_a_drag_copies_through_conpty_and_the_hosts_paste_is_dropped_under_windows_terminal`, `clp_04_a_drag_copies_through_conpty_and_the_hosts_paste_is_dropped_under_vs_code`, `clp_04_a_press_reaches_a_program_that_takes_the_mouse_under_windows_terminal`, `clp_04_a_press_reaches_a_program_that_takes_the_mouse_under_vs_code` |
| CLP-05 Monitor: a Snapshot copy of the whole screen keeps the mode on and drops the host's paste; a key ends the mode and reaches the session | `tests/look_windows.rs`: `clp_05_a_snapshot_copy_keeps_the_mode_and_drops_the_hosts_paste_under_windows_terminal`, `clp_05_a_snapshot_copy_keeps_the_mode_and_drops_the_hosts_paste_under_vs_code` |
| DRW-04 Monitor: clicks and wheel notches reach the small drawer, the session beside it and the sessions list as console input | `tests/look_windows.rs`: `drw_04_clicks_and_the_wheel_reach_the_drawers_as_console_input_under_windows_terminal`, `drw_04_clicks_and_the_wheel_reach_the_drawers_as_console_input_under_vs_code` |
| DRW-03 Monitor: every key of the drawer's table arrives as itself in the small drawer and the sessions list, each Escape alone where the host speaks the kitty keyboard protocol, and no session reads any | `tests/look_windows.rs`: `drw_03_every_key_of_the_drawers_table_arrives_as_itself_under_windows_terminal`, `drw_03_every_key_of_the_drawers_table_arrives_as_itself_under_an_older_windows_terminal`, `drw_03_every_key_of_the_drawers_table_arrives_as_itself_under_vs_code` |
| KEY-14 Monitor: prefix `Tab` and prefix `Shift+Tab` move the keys between the session and the small drawer, saved as small; plain, they reach the program only from the session | `tests/look_windows.rs`: `key_14_tab_and_shift_tab_move_the_keys_between_the_areas_under_windows_terminal`, `key_14_tab_and_shift_tab_move_the_keys_between_the_areas_under_vs_code` |
| INP-02 Monitor (#2316): a cursor key read a byte at a time (test build only), and 100 typed in one write, arrive whole with no Escape of their own, and an Escape alone then arrives | `tests/monitor_windows.rs`: `inp_02_a_read_cut_after_a_keys_escape_sends_none_under_an_older_windows_terminal`, `inp_02_a_burst_of_cursor_keys_sends_no_escape_under_an_older_windows_terminal` |
| INP-06 Monitor: on a host too short, a key record and a paste each flash `Terminal too small` for one beat of the interface's clock and reach no program (test build only) | `tests/look_windows.rs`: `inp_06_a_dropped_key_record_flashes_the_reason_for_one_beat_under_windows_terminal`, `inp_06_a_dropped_key_record_flashes_the_reason_for_one_beat_under_vs_code` |
| TST-10 Monitor, Fault: a tip's count is kept in the Windows home across restarts; a broken file is replaced with a backup; a folder at the file's name shows the notice, no tip, and stays | `tests/look_windows.rs`: `tst_10_a_tips_count_is_kept_in_the_windows_home_under_windows_terminal`, `tst_10_a_tips_count_is_kept_in_the_windows_home_under_vs_code` |
| ANN-04 Monitor: every key of the editor's table in the name and the note, Revert by `Ctrl+R` and by a click on its cue, clicks that move the keys and save, and the wheel over the note | `tests/look_windows.rs`: `ann_04_every_key_of_the_editors_table_arrives_as_itself_under_windows_terminal`, `ann_04_every_key_of_the_editors_table_arrives_as_itself_under_vs_code` |
| ANN-05 Monitor: a paste past the name's and the note's limits is cleaned and cut on whole characters, one outside the basic plane among them, with no message, and a cleared name is unset | `tests/look_windows.rs`: `ann_05_a_paste_past_a_limit_is_cut_on_whole_characters_under_windows_terminal`, `ann_05_a_paste_past_a_limit_is_cut_on_whole_characters_under_vs_code` |
| ANN-03 Monitor: the arrow keys and clicks on the swatches choose in the picker, the colour being picked shows on the frame, the band and the heading, and each choice is saved | `tests/look_windows.rs`: `ann_03_the_picker_takes_arrow_records_and_clicks_under_windows_terminal`, `ann_03_the_picker_takes_arrow_records_and_clicks_under_vs_code` |

## Monitor link scenarios on Windows (#550, #551, #552)

The Pair layer of the monitor link scenarios on Windows: a packaged relay
and packaged hub monitors, each in its own climon2 home, over loopback,
with real session daemons behind the relay, under the Windows Terminal
model. The Relay layer rows are the packaged relay run from `pwsh` under
both host models (`tests/relay_windows.rs`). The scenarios are
`docs/for-humans/behaviour/monitor-link/acceptance.md`'s; each test's doc
comment names the scenarios it proves.

| Scenario | Named test |
|---|---|
| PAIR-01 Pair: `c2 monitor pair` pairs and then links, reports paired only once the first pinned-key link succeeds, and the links dialog pairs | `tests/pair_windows.rs`: `pair_01_c2_monitor_pair_pairs_and_then_links`, `pair_01_a_relay_whose_first_link_fails_is_not_reported_as_paired`; `tests/dialog_windows.rs`: `pair_09_the_dialog_pairs_names_and_pairs_again` |
| PAIR-04 Pair: each pairing failure is named, by command with 125 and in the links dialog, and an edited share fails the pairing | `tests/pair_windows.rs`: `pair_04_each_failure_is_named_with_125`, `pair_04_an_edited_share_fails_the_pairing`; `tests/dialog_windows.rs`: `pair_09_the_dialog_pairs_names_and_pairs_again` |
| PAIR-07 Pair: a hub monitor stopped before its first link is kept by the relay and remembers nothing | `tests/pair_windows.rs`: `pair_07_a_hub_monitor_stopped_before_its_first_link_is_kept_by_the_relay` |
| PAIR-08 Pair: only a successful pairing replaces the link | `tests/pair_windows.rs`: `pair_08_only_a_successful_pairing_replaces_the_link` |
| PAIR-09 Pair: naming, free suffixes, a full store and a full relay, pairing again with only a PIN, and the dialog's form | `tests/commands_windows.rs`: `pair_09_the_command_takes_a_free_suffix_and_checks_before_dialling`, `pair_09_a_full_relay_refuses_with_a_reason_the_command_gives`; `tests/forget_windows.rs`: `sto_03_a_forgotten_hub_monitor_stops_redialling_and_pairs_again_with_a_pin`; `tests/dialog_windows.rs`: `pair_09_the_dialog_pairs_names_and_pairs_again` |
| PAIR-10 Pair: the PIN comes only from the prompt or stdin | `tests/pair_windows.rs`: `pair_10_the_pin_comes_only_from_the_prompt_or_stdin` |
| RLY-01 Relay: `c2 relay` binds its listener at the start and shows the port bound, under each host model | `tests/relay_windows.rs`: `the_relay_listens_and_stops_from_its_menu_under_windows_terminal`, `the_relay_listens_and_stops_from_its_menu_under_vs_code` |
| RLY-02-W Relay: the menu's stop ends the relay with 0, a Ctrl+C or Ctrl+Break event with 130 and closing its console with 129, each closing a linked stand-in's link as stopping, under each host model | `tests/relay_windows.rs`: `the_relay_listens_and_stops_from_its_menu_under_windows_terminal`, `the_relay_listens_and_stops_from_its_menu_under_vs_code`, `console_events_stop_the_relay_with_130_under_windows_terminal`, `console_events_stop_the_relay_with_130_under_vs_code`, `closing_the_console_stops_the_relay_with_129_under_windows_terminal`, `closing_the_console_stops_the_relay_with_129_under_vs_code` |
| RLY-02-W Pair: each stop of a packaged relay closes a packaged hub monitor's link as stopping | `tests/pair_windows.rs`: `rly_02_w_each_stop_closes_a_hub_monitors_link_as_stopping` |
| RLY-03 Relay: `--listen` with port 0 binds the port Windows picked, under each host model | `tests/relay_windows.rs`: `the_relay_listens_and_stops_from_its_menu_under_windows_terminal`, `the_relay_listens_and_stops_from_its_menu_under_vs_code` |
| WLNK-08 Relay: `c2 relay` and `c2 r` run the installed product's own `climon2-relay.exe` (from the release zip in the archive run), and a version without one fails naming it | `tests/relay_windows.rs`: `the_relay_listens_and_stops_from_its_menu_under_windows_terminal`, `the_relay_listens_and_stops_from_its_menu_under_vs_code`, `a_version_without_a_relay_fails_naming_the_version` |
| WLNK-04 Relay supplement: a closed console, not the sign-out and shutdown events themselves, stops a linked relay with 129 after it sends the link's Close | `tests/relay_windows.rs`: `closing_the_console_stops_the_relay_with_129_under_windows_terminal`, `closing_the_console_stops_the_relay_with_129_under_vs_code` |
| WLNK-05 Relay: on loopback the packaged relay warns of no firewall (the address that is not loopback is the relay's unit tests') | `tests/relay_windows.rs`: `the_relay_listens_and_stops_from_its_menu_under_windows_terminal`, `the_relay_listens_and_stops_from_its_menu_under_vs_code` |
| AUTH-01 Pair: a remembered hub monitor links with no prompt and is shown | `tests/authority_windows.rs`: `auth_01_a_remembered_hub_monitor_links_with_no_prompt_and_is_shown` |
| AUTH-02 Pair: a second remembered hub monitor is refused as busy and the link stays | `tests/authority_windows.rs`: `auth_03_busy_cut_hold_accept_and_stop_each_close_with_their_reason` |
| AUTH-03 Relay and Pair: cut, hold, accept and stop each close with their reason | `tests/authority_windows.rs`: `auth_03_busy_cut_hold_accept_and_stop_each_close_with_their_reason` |
| AUTH-04 Pair: a held relay refuses every hub monitor as on hold and keeps every pairing | `tests/authority_windows.rs`: `auth_03_busy_cut_hold_accept_and_stop_each_close_with_their_reason` |
| AUTH-05 Pair: a disconnected relay stays disconnected until reconnected | `tests/authority_windows.rs`: `auth_05_a_disconnected_relay_stays_disconnected_until_reconnected` |
| AUTH-06 Relay and Pair: the relay shows the linked hub monitor and the sessions it serves | `tests/authority_windows.rs`: `auth_01_a_remembered_hub_monitor_links_with_no_prompt_and_is_shown` |
| STO-01 Pair: each side keeps its pairing in its own files | `tests/security_windows.rs`: `sto_01_each_side_keeps_its_pairing_in_its_own_files` |
| STO-03 Pair: a forgotten hub monitor stops redialling, whether linked or offline, and so does every running monitor of its home | `tests/forget_windows.rs`: `sto_03_a_forgotten_hub_monitor_stops_redialling_and_pairs_again_with_a_pin`, `sto_03_a_hub_monitor_forgotten_offline_learns_it_on_its_next_dial`; `tests/shared_home_windows.rs`: `home_06_a_forget_on_the_relay_reaches_every_monitor_of_the_home` |
| STO-04 Pair: forgetting a relay by command, linked or unreachable | `tests/forget_windows.rs`: `sto_04_forgetting_a_linked_relay_closes_its_link_and_the_relay_drops_it`, `sto_04_a_relay_forgotten_while_unreachable_keeps_a_stale_entry` |
| STO-05 Pair (#709): two monitors of one home each have the full links dialog and the ordinary strip, and each applies a pairing, a disconnect, a reconnect, an edit and a forget made in either dialog to its own link; an edit form writes only the fields its user changed; an edit of a relay forgotten meanwhile is refused as no longer remembered; no `links\monitor.lock` is made and one left behind is ignored; each running monitor keeps a status file and a lock of its own in `links\status\` and leaves neither once it leaves (#792). The tests wait for each effect with no time bound: the second STO-05 allows is the monitor library's to show | `tests/commands_windows.rs`: `sto_05_every_monitor_has_the_full_dialog_and_follows_each_change`, `sto_05_a_form_writes_only_what_changed_and_a_forgotten_relay_is_refused`, `sto_06_every_running_monitor_acts_on_each_command` |
| STO-06 Pair: every running monitor acts on each change to the store, and dials a relay paired while it runs | `tests/commands_windows.rs`: `sto_06_every_running_monitor_acts_on_each_command`, `cmd_03_each_command_changes_the_store_and_the_running_monitor_acts`, `sto_06_a_relay_paired_while_a_monitor_runs_is_dialled` |
| HOME-01 Pair (#709): two packaged monitors of one home list a relay's sessions over a link each, with a stream each to every session; each takes control of one session in turn and the most recent takeover wins; each types, resizes, kills and deletes | `tests/shared_home_windows.rs`: `home_01_two_monitors_of_one_home_each_drive_a_remote_session` |
| HOME-02 Pair (#709, #763): a monitor that exits, one killed outright and one suspended leave the controlling monitor in control and the relay linked, and a monitor started later links with no PIN. In a test build the relay's and the monitors' clocks stand still, so the suspended monitor's link is kept at 14.999 seconds and lost at 15, and the controlling one's, heard in between, is kept | `tests/shared_home_windows/faults.rs`: `home_02_other_monitors_ending_leave_the_controlling_one_untouched` |
| HOME-05 Pair (#709) and LIM-09 as amended: a stream refused for want of room awaits resources in its own monitor only, and is admitted once the other monitor leaves | `tests/shared_home_windows.rs`: `home_05_a_refused_stream_awaits_resources_in_its_own_monitor_only` |
| HOME-06 Pair (#709): a cut, a hold, a stop, a forget, an upgrade restart and a new pairing reach every monitor of the home, a second hub home is refused as busy while one connection is up, and a new pairing's reservation admits every monitor of its home and nobody else | `tests/shared_home_windows.rs`: `home_06_a_cut_a_hold_and_a_stop_reach_every_monitor_of_the_home`, `home_06_a_forget_on_the_relay_reaches_every_monitor_of_the_home`, `home_06_a_new_pairing_closes_every_link_of_the_home_as_replaced`, `home_06_an_upgrade_restart_closes_every_link_and_every_monitor_links_again` |
| HOME-08 Pair (#710): a pairing made by command with no monitor running links a monitor started later, and two started after every monitor was closed, with no PIN; when the home last linked never moves backwards, and both monitors' dialogs and `list` show the same last-linked day (#791); after pairing again both linked monitors redial at once with the new pairing, on clocks that stand still in a test build, and the name and address are kept. The dialog pairing with two monitors running is STO-05's | `tests/shared_home_windows.rs`: `home_08_a_pairing_outlives_every_monitor_of_its_home`, `home_08_pairing_again_has_every_monitor_of_the_home_redial_at_once` |
| HOME-09 Pair (#710): a home forgotten while its monitors wait to dial a relay on hold is learnt by the first monitor to dial, and every other monitor, one started later too, shows `Pair again` and dials no more, on clocks that stand still in a test build; one new pairing links them all. A forget while several are linked is HOME-06's | `tests/shared_home_windows.rs`: `home_09_every_monitor_follows_the_first_one_told_the_relay_forgot_the_home`, `home_06_a_forget_on_the_relay_reaches_every_monitor_of_the_home` |
| STO-05 Pair (#762): a dial under way to a relay that does not answer is abandoned on a disconnect and on a forget, on a clock that stands still in a test build, so nothing but the store ends it | `tests/shared_home_windows.rs`: `sto_05_a_dial_under_way_is_abandoned_on_a_disconnect_and_a_forget` |
| STO-05 Pair (#790): two monitors waiting to redial a restarted relay both dial at once on `c2 monitor reconnect`, and again on Reconnect in one monitor's links dialog, each raising the record's `reconnects` counter; an address edit abandons a dial under way to an address that does not answer and links with the new one, and an edit while linked keeps the link. Clocks stand still in a test build | `tests/shared_home_windows/reconnects.rs`: `sto_05_a_reconnect_has_every_waiting_monitor_dial_at_once`, `sto_05_an_address_edit_abandons_a_dial_under_way_but_no_link` |
| SEC-01 Pair: two links of one pairing share no key or ciphertext | `tests/security_windows.rs`: `sec_01_two_links_of_one_pairing_share_no_key_or_ciphertext` |
| SEC-02 Pair: an altered transport unit ends the link and the hub monitor redials | `tests/security_windows.rs`: `sec_02_an_altered_unit_ends_the_link_and_the_hub_monitor_redials` |
| SEC-06 Pair: only the pinned key links, wherever the relay is | `tests/security_windows.rs`: `sec_06_only_the_pinned_key_links_wherever_the_relay_is` |
| SEC-07-W Pair: a second account that is not an administrator opens nothing of either home, the hub monitor's status folder, status file and lock included (#792) | `tests/security_windows.rs`: `sec_07_w_a_second_account_opens_nothing_of_either_home` |
| SEC-09 Pair: a stolen invitation pairs once, and a forgotten thief links nothing | `tests/forget_windows.rs`: `sec_09_a_stolen_invitation_pairs_once_and_a_forgotten_thief_links_nothing` |
| SEC-10 Relay and Pair: the blanket checks, which every Windows home with a `links` folder makes when it is dropped (`support::Home`), in every test of `tests/pair_windows.rs` and each of `tests/relay_windows.rs` that runs the packaged relay | `tests/pair_windows.rs`: `pair_01_c2_monitor_pair_pairs_and_then_links`, `pair_04_each_failure_is_named_with_125`, `pair_04_an_edited_share_fails_the_pairing`, `pair_07_a_hub_monitor_stopped_before_its_first_link_is_kept_by_the_relay`, `pair_10_the_pin_comes_only_from_the_prompt_or_stdin`, `pair_01_a_relay_whose_first_link_fails_is_not_reported_as_paired`, `pair_08_only_a_successful_pairing_replaces_the_link`, `rly_02_w_each_stop_closes_a_hub_monitors_link_as_stopping`; `tests/relay_windows.rs`: `the_relay_listens_and_stops_from_its_menu_under_windows_terminal`, `the_relay_listens_and_stops_from_its_menu_under_vs_code`, `console_events_stop_the_relay_with_130_under_windows_terminal`, `console_events_stop_the_relay_with_130_under_vs_code`, `closing_the_console_stops_the_relay_with_129_under_windows_terminal`, `closing_the_console_stops_the_relay_with_129_under_vs_code` |
| CMD-01 Pair: each command works by full name and by shortcut, against a running monitor | `tests/commands_windows.rs`: `cmd_03_each_command_changes_the_store_and_the_running_monitor_acts` |
| CMD-02 Pair: an address edit by command, to a host name, dials at once | `tests/gaps_windows.rs`: `loss_08_an_address_edit_by_command_dials_at_once` |
| CMD-03 Pair: disconnect, reconnect and edit return at once, print nothing and change the store | `tests/commands_windows.rs`: `cmd_03_each_command_changes_the_store_and_the_running_monitor_acts` |
| CMD-04 Pair (#793): with none running, `list` gives the store's one row; two monitors in different states, one linked and one waiting out a 30-second backoff after the relay restarts, give two rows by process ID with their own state, release and why; a monitor ended outright gives no row and its files stay; a disconnected relay is the store's one row; a suspended monitor shows `Not responding` once its file is over 15 seconds old, and its state again once resumed; a leftover `links\links-status.json` and `links\monitor.lock` are ignored | `tests/commands_windows.rs`: `cmd_04_list_gives_a_row_for_each_running_monitor` |
| DLG-03 Pair: the running monitor shows a relay's new name | `tests/commands_windows.rs`: `cmd_03_each_command_changes_the_store_and_the_running_monitor_acts` |
| LOG-01 Relay and Pair: each side records its links in its own general log | `tests/records_windows.rs`: `log_01_each_side_records_its_links_in_its_own_general_log` |
| LOG-03 Relay and Pair: refusals are recorded once; cut, accept, forget and stop each once; the relay records a remote session's control by session id only | `tests/records_windows.rs`: `log_03_refusals_are_recorded_once_and_cut_accept_and_forget_each_once`; `tests/streams_windows.rs`: `str_01_the_hub_monitor_drives_a_remote_session_as_a_local_one` |
| LOG-06 Pair: the hub monitor records link changes, not every dial | `tests/records_windows.rs`: `log_06_the_hub_monitor_records_link_changes_not_every_dial` |
| HOME-11 Pair (#714): three packaged monitors of one home each log 8 digits of their monitor instance once, and the relay's link up, link ended, counters and session records name each connection by the same digits and count the monitors linked; a cut is one record for the hub home and then one "link ended" for each connection | `tests/records_windows.rs`: `home_11_both_logs_name_each_monitor_of_a_home_by_the_same_eight_digits` |
| ADV-01 Relay and Pair: two relays' sessions join the hub monitor's list by machine | `tests/remote_windows.rs`: `adv_01_two_relays_sessions_join_the_hub_monitors_list_by_machine` |
| ADV-02 Pair: each advertised session carries what it ran and nothing private | `tests/limits_windows.rs`: `adv_02_each_advertised_session_carries_what_it_ran_and_nothing_private` |
| ADV-03 Relay and Pair: a relay running inside a session of its own advertises its sessions | `tests/remote_windows.rs`: `adv_01_two_relays_sessions_join_the_hub_monitors_list_by_machine` |
| ADV-04 Pair: only proof withdraws a session, and a reconnect takes a fresh snapshot | `tests/remote_windows.rs`: `adv_04_only_proof_withdraws_a_session_and_a_reconnect_takes_a_fresh_snapshot` |
| ADV-05 Pair: one session id locally and on two relays is three rows | `tests/remote_windows.rs`: `adv_05_one_session_id_locally_and_on_two_relays_is_three_rows` |
| ADV-06 Relay and Pair: a relay with more sessions than it may advertise says so | `tests/limits_windows.rs`: `adv_06_a_relay_with_more_sessions_than_it_may_advertise_says_so` |
| STR-01 Pair: the hub monitor drives a remote session as a local one | `tests/streams_windows.rs`: `str_01_the_hub_monitor_drives_a_remote_session_as_a_local_one` |
| STR-02 Pair: a reconnect means new client instances and new streams | `tests/streams_windows.rs`: `str_02_a_reconnect_means_new_instances_and_new_streams` |
| STR-04 Pair: a client library that fails to load is a failed start | `tests/streams_windows.rs`: `str_04_a_library_that_fails_to_load_is_a_failed_start` |
| STR-05 Pair: a remote session's status arrives through its own stream | `tests/streams_windows.rs`: `str_01_the_hub_monitor_drives_a_remote_session_as_a_local_one` |
| STR-06 Pair: a local client always takes a remote session back | `tests/streams_windows.rs`: `str_06_a_local_client_always_takes_a_remote_session_back` |
| STR-07 Pair, Fault (ADR 0023): a remote copy is announced, and pulled across the link and sent only on the copy key; one made during a link gap is announced when the link returns | `tests/streams_windows.rs`: `str_07_a_remote_copy_is_announced_and_pulled_only_on_the_copy_key`, `str_07_a_copy_made_during_a_link_gap_is_announced_when_the_link_returns` |
| LIM-07 Pair: remote sessions count against the hub monitor's own limits | `tests/limits_windows.rs`: `lim_07_remote_sessions_count_against_the_hub_monitors_own_limits` |
| LIM-09 Pair: a full relay is awaited and admits once it has room | `tests/limits_windows.rs`: `lim_09_a_full_relay_is_awaited_and_admits_once_it_has_room` |
| LIM-10 Pair: a flooding remote session never stalls the link | `tests/limits_windows.rs`: `lim_10_a_flooding_remote_session_never_stalls_the_link` |
| REV-05 Pair: relays of other releases are listed alike, and the relay shows the hub monitor's release | `tests/revisions_windows.rs`: `rev_05_relays_of_other_releases_are_listed_alike`; `tests/authority_windows.rs`: `auth_01_a_remembered_hub_monitor_links_with_no_prompt_and_is_shown` |
| REV-06-W Relay and Pair: the relay serves each session through its own release | `tests/revisions_windows.rs`: `rev_06_the_relay_serves_each_session_through_its_own_release` |
| REV-08-W Pair: the relay restarts into the new version for an upgrade (#551) | `tests/upgrade_windows.rs`: `rev_08_w_the_relay_restarts_into_the_new_version_and_relinks_without_a_pin`, `rev_08_w_a_live_invitation_holds_the_restart_until_it_ends`, `rev_08_w_a_hold_survives_the_restart`, `rev_08_w_a_new_version_that_fails_to_start_shows_its_error_and_nothing_falls_back`, `rev_08_w_a_console_event_stops_the_new_relay_and_the_old_one_passes_it_through`, `rev_08_w_closing_the_console_ends_both_relays` |
| LOSS-02 and AUTH-04 Pair: the upgrade restart leaves each session to its succession (#551) | `tests/upgrade_windows.rs`: `loss_02_the_upgrade_restart_leaves_each_session_to_its_succession` |
| LOSS-01 Pair: a link silent one way is lost within 15 seconds by either end | `tests/loss_windows.rs`: `loss_01_a_link_silent_one_way_is_lost_within_15_seconds_by_either_end` |
| LOSS-02 Pair: every ending leaves each session to its succession | `tests/loss_windows.rs`: `loss_02_every_ending_leaves_each_session_to_its_succession` |
| LOSS-04 Pair: a killed relay ends only the ordinary session it alone held | `tests/loss_windows.rs`: `loss_04_a_killed_relay_ends_only_the_ordinary_session_it_alone_held` |
| LOSS-05 Pair: both ends notice a lost link | `tests/loss_windows.rs`: `loss_01_a_link_silent_one_way_is_lost_within_15_seconds_by_either_end` |
| LOSS-06 Pair: only the selected session is taken back, whoever took it meanwhile; one not controlled at the drop recovers passively | `tests/gaps_windows.rs`: `loss_06_only_the_selected_session_is_taken_back_whoever_took_it`, `loss_06_a_session_not_controlled_at_the_drop_recovers_passively` |
| LOSS-07 Pair: a lost relay is redialled by the backoff, and a refusing one every 60 seconds | `tests/loss_windows.rs`: `loss_07_a_lost_relay_is_redialled_by_the_backoff_until_it_returns`, `loss_07_a_refusing_relay_is_redialled_every_60_seconds` |
| LOSS-08 Pair: an address edit or a reconnect dials a waiting relay at once | `tests/gaps_windows.rs`: `loss_08_an_address_edit_by_command_dials_at_once`, `loss_08_an_address_edit_and_reconnect_dial_at_once` |
| LOSS-09 Pair: a new connection supersedes a half-dead one, and the screen of a link lost to silence | `tests/loss_windows.rs`: `loss_09_a_new_connection_supersedes_a_half_dead_one`, `loss_01_a_link_silent_one_way_is_lost_within_15_seconds_by_either_end` |
| HOME-07 Relay: a session that several linked monitors of one hub home open is marked with how many have it open, and with one linked monitor its row reads as it always did | `tests/authority_windows.rs`: `home_07_a_session_several_monitors_open_is_marked_with_how_many` |
