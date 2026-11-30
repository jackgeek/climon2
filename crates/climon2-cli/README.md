# climon2-cli

CLI orchestration for `exec [--force] [--headless] [--nested] COMMAND [ARG...]`, `attach SESSION-ID`,
`kill SESSION-ID`, `list [--json]`, `monitor`, `relay` and `home [release]`. Each command has a
single-letter shortcut that is a pure synonym (`x`, `a`, `k`, `l`, `m`, `r`, `h`), `-h` is the short form of `--headless`, `-n` of
`--nested` (#139), and help has only `--help` (#287). exec's options come
before the command, in either order, each at most once. `--force` (ADR 0014) is one of exec's options and the first argument of
attach, kill, list, monitor and relay. The usage string is
`usage: c2 exec|x [--force] [--headless|-h] [--nested|-n] <command> [args...] | attach|a [--force] <session-id> | kill|k [--force] <session-id> | list|l [--force] [--json] | monitor|m [--force] [pair|p <host:port>|<relay> [--name <name>], list|l [--json], edit|e <relay> [--name <name>] [--address <host:port>], disconnect|d <relay>, reconnect|r <relay>, forget|f <relay>] | relay|r [--force] [--listen <ip>:<port>] | home|h [release [--force]]`.

`run(arguments: impl IntoIterator<Item = OsString>) -> Result<u32, Error>`
excludes argv[0]. `Error` exposes `code`, `message`, and optional absolute `logs`.
A successful ordinary exec or attach replaces the CLI process with the metadata
version's client; a successful headless exec returns 0; a successful monitor
or relay replaces it with the CLI's own version's `climon2-monitor` or
`climon2-relay`. Usage errors
(including a malformed session selector) are 2; climon2 failures are 125; daemon
startup preserves 126/127.

On Windows the CLI answers help, version and usage errors (#315) and runs
`list` (#316), `exec` (#317, #321), `attach` (#321), `kill` (#318, #321) and
`monitor` (#327) through the same general-log dispatch as Unix. Windows cannot
replace a process, so where Unix execs the client or the monitor
(`src/unix.rs`; `src/monitor.rs` is shared and hands off through
`exec_client`) the Windows CLI starts it and waits, by the launcher's rules,
through `climon2-platform`'s `handoff` seam: Ctrl+C and Ctrl+Break are the
client's, a close waits three seconds for the client and then exits 129, and
the CLI exits with the client's raw status. `kill` keeps the same console
rules while it waits. Before `exec` touches the home it resolves the command
as the daemon will (`climon2-platform`'s `command` seam, #322); a `.bat` or
`.cmd` command with an argument `cmd.exe` cannot pass unchanged (CR, LF or
NUL) is a usage error, 2, and nothing starts. An ordinary `exec` that cannot start its client ends
the daemon it started (`daemon::stop`), as Unix stops it with signals.
`src/client.rs` holds what `attach` and `kill` share: selecting one live
session and the session version's client command.
Every command that uses a climon2 home checks its owner first, in `logged`,
before it prunes logs or starts, attaches, lists or kills anything (ADR 0014,
#133). A home another machine or container owns exits 125 with the refusal,
unless `--force` was given (`CliArgs::Forced`; among `exec`'s options, in any
order with `--headless` and `--nested`, and first for the others). The owner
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
`issue133_the_owner_releases_only_once_its_sessions_have_ended` and, on Unix,
`issue133_home_release_is_refused_while_sessions_run_here`.
`tests/list_windows.rs` proves `list` with no sessions, the reclaim of a
stale session whose daemon has exited, the sessions it keeps, and a live
session listed to the width of a pinned-ConPTY console.
`tests/exec_windows.rs` runs a version folder of the CLI, daemon and pinned
ConPTY outside cargo's job (which refuses breakaway): a headless session is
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
`kill` of a headless session exits 0 once the session is cleaned up, after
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
while the `CLIMON2_CLI_HOLD` test hook holds `exec` before its client. It is
a test binary of its own so that it never runs beside `exec_windows.rs`'s
kill tests.
`tests/monitor_windows.rs` drives the monitor on Windows (#327): without
console handles `c2 monitor` and `c2 m` refuse to start, and a missing
`climon2-monitor.exe` fails naming its version. From `pwsh`, with sessions
running `pwsh` scripts, the monitor lists them, the selector switches
between them, typed keys (Ctrl+C as `0x03`) reach only the selected one,
a resize redraws the monitor and resizes the selected session, a session
needing attention is toasted with one bell, the host hears only the
monitor's own attention reports, prefix+j jumps to it, and prefix+x exits 0
leaving every session running. Each of these runs under both the Windows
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
closing the host of a client attached to a headless session leaves the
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
`tests/fullscreen_windows.rs` (#328) runs the pinned vim and Microsoft Edit
(`climon2-test-term`'s `App`) under both host models: from a session's `pwsh`
each opens a document, adds a line, detaches, reattaches restored, follows a
resize, saves and quits to the shell's restored main screen; and `c2 kill` of
a session running either ends its client with its close status, vim's `0x1`
or Edit's `0xC000013A`. Like `sessions_windows.rs`, it stays out of each mutant's run.
`tests/shells_windows.rs` (#328) runs the shell subset: from Windows
PowerShell 5.1 and from `cmd.exe`, a session of the same shell starts, runs a
command, passes a child's status, is interrupted by Ctrl+C, detaches,
reattaches restored, and gives the outer shell 7 on `exit 7` and
`0xC000013A` when killed. It too stays out of each mutant's run.

The `test-hooks` feature adds `CLIMON2_CLI_HOLD` (the client hand-off waits
for a file) and `CLIMON2_CLI_CWD` (it stands in for the working directory the
session's command starts in). On Unix `climon2-test-term` enables it; on
Windows the CLI's dev-dependency on itself does. Release builds never do.

Home is resolved, created and canonicalized once. Common dispatch opens the
general log and prunes old logs before any command. Exec reads and validates the
whole `config.jsonc`, its `monitor` section included, then, unless headless,
checks stdin and stdout TTYs, all before any session side effect. It resolves
canonical companions
from its own canonical version-layout path and generates one v4 GUID. Core
projects the exact OS-string command environment (a depth overflow is 125
here, recorded in the general log, which the error names). It then resolves
the runtime directory and the working directory (126), so a start bound to
fail is never offered. Then, for a nested start without `--nested` (#139), a headless exec
prints core's nesting warning to stderr. An ordinary exec instead opens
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
or 80x24 when stdin is not a terminal (only possible for headless exec). It
is taken as the daemon starts, after any nested prompt, so for a nested
start it is the size when Enter answers the prompt (#437).

Daemon startup uses the exact private interface documented in
`../climon2-daemon/README.md`, including `--scrollback-max-rows` and the
notification assembly limits (`--assembly-records`, `--assembly-bytes`,
`--assembly-ms`, from `monitor.limits`) and `--clipboard offer|passthrough`
(`client.clipboard`, #476) from the validated configuration and `--lifetime ordinary|headless`; readiness fd and
untouched command arguments are appended inside the platform spawn callback. The
real five-second readiness deadline cleans metadata/socket on failure. After
Ready, an armed guard sends TERM to the daemon, waits up to six seconds, then
KILLs it if metadata/client handoff fails. Headless exec instead disarms the
guard, leaving the session running, writes the session ID and a newline to
stdout and exits 0; when stdout cannot be written, it only logs that and still
exits 0. The exact frozen client invocation is derived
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
live session whose capabilities or state are malformed.

The parent-owned list interface is `list::run(home: &Path, json: bool) ->
io::Result<()>`, called after common logging/pruning. Columns are SESSION,
CREATED, VERSION, STATE and CLIENTS (from the daemon's hello extensions,
`unknown` when not advertised or malformed, which is logged), COMMAND and ARGS;
`--json` adds a `state` object or `null`.

Attach discovers live sessions and resolves an exact ID or unique prefix (1 to
32 hex digits; none or several matches is 125). It then requires the daemon's
`attach` and `client-startup-v1` capabilities, refuses self-attachment
(`cannot attach to the current session`) and non-TTY use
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

Relay (#499) takes one flag, `--listen <ip>:<port>`, whose value is an IP
literal and a port; anything else is a usage error (2). After the common
general log is opened, it finds `<executable home>/<own version>/climon2-relay`
the same way and replaces the CLI with it, passing the flag on as it was
parsed. If that fails it reports `cannot start the climon2 <version> relay: …`
with 125. The relay reads `relay.listen`, needs a terminal and takes the
home's relay lock itself ([`climon2-relay`](../climon2-relay/README.md)).
Tested by `tests/relay.rs`, with a recording relay in a version folder.

Kill never reads configuration. It selects one live session the same way,
requires the `kill` and `client-startup-v1` capabilities, and spawns that
session's version of the client with a `kill` envelope and null stdin/stdout.
One ten-second deadline runs from selection to confirmation; the client's own
status is returned (0 after confirmed termination). On expiry the CLI kills and
reaps only its own helper and fails with 125
`termination of session <id> was not confirmed`. The client kills through its
version folder's client library (#100), whose `kill_ms` equals this bound and
reports an expiry with the same message. Ordinary attach goes through the same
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

`tests/exec.rs` drives copied real sibling binaries in a version install layout:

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
  `a_nested_headless_start_warns_without_waiting_unless_deliberate`,
  `the_nested_prompt_shows_on_the_terminal_when_stderr_is_redirected`,
  `a_signal_while_the_prompt_waits_exits_with_its_status_and_restores_the_terminal`,
  `after_enter_sigterm_and_sighup_end_exec_while_the_session_starts`,
  `a_nested_start_from_a_deleted_working_directory_fails_before_the_prompt`
  (#139)
- `a_resize_while_the_prompt_waits_is_the_size_the_session_starts_at`
  (#437; uses `CLIMON2_CLI_HOLD`). `tests/exec_windows.rs` has a test of the
  same name, and also
  `a_nested_session_is_released_only_once_its_client_has_attached` (uses
  `CLIMON2_CLI_HOLD`) and
  `the_tests_start_exec_outside_the_session_they_run_in`, which runs again
  with `CLIMON2_SESSION_ID` and `CLIMON2_SESSION_DEPTH` set and shows the
  tests' builders clear them.
- `actual_nested_bash_session_increments_depth_and_sees_the_fixed_terminal_identity`
- `startup_failure_codes_and_signal_exit_are_preserved`
- `resizing_outer_terminal_resizes_the_running_command`
- `missing_client_after_ready_cleans_command_and_names_version_with_logs`,
  `unexecutable_client_after_ready_cleans_daemon_and_command`,
  `never_ready_daemon_is_killed_after_real_five_seconds`
- `kill_terminates_a_detached_session_silently_after_cleanup`,
  `kill_while_attached_gives_the_client_the_signal_status`,
  `an_unconfirmed_kill_fails_at_the_deadline_and_reaps_only_its_helper`
- `attach_overwrites_an_inherited_kill_envelope`
- `a_config_edit_before_the_client_starts_changes_neither_client_nor_daemon`
  (uses `CLIMON2_CLI_HOLD`; also LIM-01, exec-provided assembly limits: a
  later edit leaves the daemon's notification assembly limits unchanged)

Headless exec (`exec --headless`, HDL-01 and the confirmed headless scenarios)
is proven through the installed launcher in `../climon2-e2e/tests/headless.rs`;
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
`tests/scaffold.rs` checks the exact usage line.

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
discovery deadline.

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
discards keys typed while it restores, so before input that must reach the session
`type_until` retypes a harmless line until its echo appears, and the input is then
sent once. Where typing would only end the command, the command waits instead for
an acknowledgement file the test creates (the fixture's `FIXTURE_REPORT_RELEASE`);
the zero-size case's fixture prints the size and exits, so that test types nothing.

## Specification mapping

| Scenario | Named test |
|---|---|
| CFG-01 (exec case): exec refuses invalid `monitor` settings, as it does an invalid `scrollback`, before a session exists | `invalid_exec_config_is_rejected_before_session_side_effects` (`tests/exec.rs`) |
| LIM-01 (exec-provided assembly limits): exec passes the notification assembly limits it validated to the daemon, and a later configuration edit leaves them unchanged | `a_config_edit_before_the_client_starts_changes_neither_client_nor_daemon` (`tests/exec.rs`) |
| CFG-01 (attach case): attach ignores an invalid `monitor` section, validating only `client` | `attach_validates_only_the_client_configuration` (`tests/attach.rs`) |
| DSC-06 (CLI part): `list` discovery, stale cleanup, probing, ordering and output are unchanged after discovery moved into `climon2-discovery` | `tests/list.rs`: `malformed_metadata_is_hidden_warned_and_never_deleted`, `stale_cleanup_requires_connection_refusal_and_proven_dead_identity`, `uncertain_linux_daemon_identity_is_warned_and_metadata_is_retained` (Linux), `already_missing_stale_socket_does_not_report_cleanup_failure`, `gone_pid_is_stale_but_wrong_or_malformed_hello_never_is`, `list_args_fit_the_real_stdout_terminal_width`, `live_daemon_list_preserves_the_controlling_session_and_json_arguments`, `failed_hello_retains_artifacts_under_a_single_two_second_deadline`, `stalled_partial_hello_does_not_block_past_the_discovery_deadline`, `stale_metadata_cannot_unlink_a_regular_file_as_a_socket`, `frozen_probes_are_concurrent_and_sort_newest_first`, `malformed_hello_extensions_are_logged_and_the_session_stays_live` |
| DSC-06 (CLI part): `attach` and `kill` select exactly one live session and refuse the sessions they cannot serve, as before | `tests/attach.rs`: `a_selector_must_match_exactly_one_live_session`, `a_session_without_attach_capabilities_is_refused`, `a_session_cannot_attach_to_itself`, `attach_needs_a_terminal`, `a_session_of_an_uninstalled_version_names_that_version`, `kill_selects_exactly_one_live_session`, `kill_refuses_an_older_session_without_capabilities`, `kill_of_an_uninstalled_version_names_that_version_and_ignores_config`, `attach_validates_only_the_client_configuration` |
| DSC-06 (CLI part): `attach` and `kill` of real sessions, with their statuses and cleanup, are unchanged | `tests/exec.rs`: `packaged_client_can_detach_and_reattach_to_a_live_session`, `kill_terminates_a_detached_session_silently_after_cleanup`, `kill_while_attached_gives_the_client_the_signal_status`, `attach_overwrites_an_inherited_kill_envelope`, `an_unconfirmed_kill_fails_at_the_deadline_and_reaps_only_its_helper` |
| DSC-06 (CLI part): the general log keeps each probe diagnostic, once per session, with its level, target and errno | `tests/list.rs`: `every_probe_diagnostic_is_logged_once_with_its_errno` |
| WIN-01 Contract (docs/for-humans/windows/qualification.md): closing the host ends an attached ordinary session's client with 129 and the session with it, leaves a headless session running, and a detached session survives and reattaches, under both host models | `tests/packaged_windows.rs`: `closing_the_host_ends_the_client_with_129_and_the_ordinary_session_with_it`, `closing_the_host_of_a_headless_sessions_client_leaves_the_session_running`, `a_detached_session_survives_its_host_closing_and_reattaches`; `tests/host_models_windows.rs`: `closing_a_vs_code_host_hangs_up_its_ordinary_session`, `a_headless_session_outlives_a_closed_vs_code_host_and_reattaches_restored` |
| WIN-02 Contract: `c2 kill` ends every attached client of a `pwsh`, `powershell` or `cmd.exe` session with the shell's measured close status, and the client of a vim or Microsoft Edit session with the app's (vim `0x1`, Edit `0xC000013A`) | `tests/packaged_windows.rs`: `kill_ends_every_attached_client_with_the_shells_close_status`; `tests/fullscreen_windows.rs`: `kill_ends_an_apps_attached_client_with_the_apps_close_status` |
| WIN-03 Contract: a job that allows breakaway leaves the session alive after the host; a job that refuses it, or `Start-Process -Wait` from either PowerShell, exits 125 | `tests/packaged_windows.rs`: `from_a_job_that_allows_breakaway_exec_starts_a_session_that_survives_the_host`, `from_a_job_that_refuses_breakaway_exec_exits_125`, `through_start_process_wait_from_each_powershell_exec_exits_125` |
| WIN-04 Contract: the key table reaches the session as the expected bytes under each host model | `tests/host_models_windows.rs`: `the_key_table_arrives_in_the_session_as_the_expected_bytes_under_windows_terminal`, `the_key_table_arrives_in_the_session_as_the_expected_bytes_under_vs_code` |
| WIN-05 Contract: `exec` and `attach` refuse a redirected stdin or stdout | `tests/host_models_windows.rs`: `exec_and_attach_refuse_a_redirected_stdin_or_stdout` |
| WIN-06 Contract: with a bundled ConPTY file missing, `exec` exits 125 | `tests/exec_windows.rs`: `exec_exits_125_when_a_bundled_conpty_file_is_missing` |
| WIN-07 Contract: commands resolve in `PATH` and `PATHEXT` order, and a batch argument `cmd.exe` cannot represent exits 2 | `tests/exec_windows.rs`: `a_command_resolves_through_path_and_pathext_in_order`, `a_batch_argument_cmd_cannot_represent_exits_2_before_anything_starts` |
| WIN-08 Contract: ConPTY's start-up negotiation never reaches the host, under each host model | `tests/host_models_windows.rs`: `a_session_negotiates_nothing_with_the_host_and_follows_its_size_under_windows_terminal`, `a_session_negotiates_nothing_with_the_host_and_follows_its_size_under_vs_code` |
| WIN-09 Contract: Ctrl+Break under the Windows Terminal model ends a program using the default handler and the shell survives (#326) | `tests/packaged_windows.rs`: `ctrl_break_reaches_the_program_in_the_session_and_the_shell_survives` |
| WIN-10 Contract: `0xC000013A`, `259` and `0xFFFFFFFF` pass unchanged through the client, the CLI and the launcher | `tests/packaged_windows.rs`: `full_width_statuses_pass_through_the_client_the_cli_and_the_launcher` |
| WIN-11 Contract: `exec` from a working directory over 260 characters exits 126 | `tests/exec_windows.rs`: `exec_from_a_working_directory_over_260_characters_exits_126` |
